package account

import (
	"fmt"
	"strings"
	"testing"
)

func TestPasswordsGoOverPlainHTTPOnlyWhileDeveloping(t *testing.T) {
	for _, server := range []string{
		"http://localhost:8000", "http://127.0.0.1:8000", "http://10.0.2.2:8000", "http://192.168.1.20:8000/",
		"http://notebook.test", "http://laptop.local:8000", "http://[::1]:8000", "http://[fd00::5]",
	} {
		if _, err := signInServer(server); err != nil {
			t.Errorf("%s is while developing: %v", server, err)
		}
	}
	for _, server := range []string{
		"http://example.com", "HTTP://example.com", "Http://8.8.8.8", "http://example.com.evil", "http://[2001:db8::1]",
		"http://localhost@example.com", "https://name:secret@example.com", "ftp://example.com", "example.com",
	} {
		if _, err := signInServer(server); err == nil {
			t.Errorf("%s is on the internet, or no address", server)
		}
	}
	if got, _ := signInServer(" HTTPS://Notebook.Example.com/app/?x=1#y "); got != "https://notebook.example.com/app" {
		t.Errorf("the address as it's asked, not %q", got)
	}
}

func TestTokensStayOutOfLogs(t *testing.T) {
	a := Account{Server: "https://example.com", Name: "Ada", Token: "secret-token"}
	for _, text := range []string{fmt.Sprint(a), fmt.Sprintf("%+v", a), fmt.Sprintf("%#v", a), fmt.Sprintf("%v", a.Remote("/api/sync/tasks")), fmt.Sprintf("%#v", a.Remote("/x"))} {
		if strings.Contains(text, "secret-token") {
			t.Fatalf("the token in %s", text)
		}
	}
}
