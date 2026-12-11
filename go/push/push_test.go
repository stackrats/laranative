package push

import (
	"crypto"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"math/big"
	"os"
	"reflect"
	"strings"
	"testing"
)

func fixture(t *testing.T, name string) []byte {
	t.Helper()
	text, err := os.ReadFile("testdata/" + name)
	if err != nil {
		t.Fatal(err)
	}
	return text
}

// parts is a JWT's header, claims, signature, and what was signed.
func parts(t *testing.T, jwt string) (map[string]any, map[string]any, []byte, []byte) {
	t.Helper()
	pieces := strings.Split(jwt, ".")
	if len(pieces) != 3 {
		t.Fatalf("a JWT, not %q", jwt)
	}
	decode := func(piece string) []byte {
		bytes, err := base64.RawURLEncoding.DecodeString(piece)
		if err != nil {
			t.Fatal(err)
		}
		return bytes
	}
	var header, claims map[string]any
	_ = json.Unmarshal(decode(pieces[0]), &header)
	_ = json.Unmarshal(decode(pieces[1]), &claims)
	return header, claims, decode(pieces[2]), []byte(pieces[0] + "." + pieces[1])
}

func TestAMessageIsWhatFirebaseAndAPNsEachWant(t *testing.T) {
	m := NewMessage("Task shared", "Buy milk").With("task", "t-1").With("count", 3).WithBadge(2)
	firebase, _ := json.Marshal(m.firebase("phone-token"))
	want := `{"message":{"android":{"notification":{"notification_count":2,"sound":"default"},"priority":"high"},` +
		`"data":{"count":"3","task":"t-1"},"notification":{"body":"Buy milk","title":"Task shared"},"token":"phone-token"}}`
	if string(firebase) != want {
		t.Fatalf("Firebase's message:\n%s\nnot\n%s", firebase, want)
	}
	apns, _ := json.Marshal(m.apns())
	want = `{"aps":{"alert":{"body":"Buy milk","title":"Task shared"},"badge":2,"sound":"default"},"count":"3","task":"t-1"}`
	if string(apns) != want {
		t.Fatalf("APNs's payload:\n%s\nnot\n%s", apns, want)
	}
	// Data called aps can't take APNs's place...
	sneaky, _ := json.Marshal(NewMessage("a", "b").With("aps", "x").WithoutSound().apns())
	if string(sneaky) != `{"aps":{"alert":{"body":"b","title":"a"}}}` {
		t.Fatalf("APNs's own aps, not %s", sneaky)
	}
	if m.Data["task"] != "t-1" || len(NewMessage("a", "b").Data) != 0 {
		t.Fatal("With copies the data, and leaves the message it came from as it was")
	}
}

func TestAPNsTokensAreSignedWithTheKeyAndKept(t *testing.T) {
	sender, err := NewSender().APNs(fixture(t, "apns-test-key.p8"), "KEY123", "TEAM456", "com.example.notes")
	if err != nil {
		t.Fatal(err)
	}
	token, err := sender.apns.bearer()
	if err != nil {
		t.Fatal(err)
	}
	header, claims, signature, signed := parts(t, token)
	if !reflect.DeepEqual(header, map[string]any{"alg": "ES256", "kid": "KEY123"}) || claims["iss"] != "TEAM456" {
		t.Fatalf("APNs's JWT, not %v %v", header, claims)
	}
	sum := sha256.Sum256(signed)
	r, s := new(big.Int).SetBytes(signature[:32]), new(big.Int).SetBytes(signature[32:])
	if len(signature) != 64 || !ecdsa.Verify(&sender.apns.key.PublicKey, sum[:], r, s) {
		t.Fatal("signed by the APNs key, as r and s")
	}
	if again, _ := sender.apns.bearer(); again != token {
		t.Fatal("APNs refuses new tokens too often: the same one, again")
	}
}

func TestGooglesAssertionIsSignedWithTheServiceAccountsKey(t *testing.T) {
	sender, err := NewSender().Firebase(fixture(t, "firebase-test-service-account.json"))
	if err != nil {
		t.Fatal(err)
	}
	f := sender.firebase
	if f.project != "laranative-test" || f.tokenURI != "https://oauth2.googleapis.com/token" {
		t.Fatalf("the service account's project and Google's token address, not %q %q", f.project, f.tokenURI)
	}
	assertion, _ := jwt(map[string]any{"alg": "RS256"}, map[string]any{"scope": firebaseScope}, func(signing []byte) ([]byte, error) {
		sum := sha256.Sum256(signing)
		return rsa.SignPKCS1v15(nil, f.key, crypto.SHA256, sum[:])
	})
	_, claims, signature, signed := parts(t, assertion)
	sum := sha256.Sum256(signed)
	if claims["scope"] != firebaseScope || rsa.VerifyPKCS1v15(&f.key.PublicKey, crypto.SHA256, sum[:], signature) != nil {
		t.Fatal("signed by the service account's key")
	}
}

func TestKeysThatArentSaySo(t *testing.T) {
	if _, err := NewSender().Firebase([]byte("{}")); err == nil {
		t.Fatal("{} isn't a service account")
	}
	if _, err := NewSender().APNs([]byte("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"), "k", "t", "a"); err == nil {
		t.Fatal("that isn't an APNs key")
	}
	if _, err := NewSender().APNs(fixture(t, "firebase-test-service-account.json"), "k", "t", "a"); err == nil {
		t.Fatal("a service account isn't an APNs key")
	}
	p384, err := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	der, err := x509.MarshalPKCS8PrivateKey(p384)
	if err != nil {
		t.Fatal(err)
	}
	p384PEM := pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: der})
	if _, err := NewSender().APNs(p384PEM, "k", "t", "a"); err == nil {
		t.Fatal("a P-384 ECDSA key must be rejected for APNs (ES256 requires P-256)")
	}
	plain := NewSender()
	if sandboxed := plain.Sandbox(); !sandboxed.sandbox || plain.sandbox {
		t.Fatal("Sandbox is a sender of its own")
	}
}

func TestPlatformsReadAsPhonesNameThemselves(t *testing.T) {
	for name, want := range map[string]Platform{"Android": Android, "ios": IOS, "iPadOS": IOS} {
		if got, ok := parsePlatform(name); !ok || got != want {
			t.Fatalf("%s is %s, not %s", name, want, got)
		}
	}
	if _, ok := parsePlatform("windows"); ok {
		t.Fatal("no push for windows")
	}
}
