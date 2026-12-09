// Package accounts is what package account shares with the packages that keep the signed-in
// account's data, which it can't import, as they import it: tables, as the account changes, and
// push, the device tokens' hashes its tokens are kept with. Laravel Rust's laranative crate has it
// all in one crate, where nothing's needed between them.
package accounts

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"strings"
	"sync"

	laranative "laranative.com/go"
)

// Digest is a device's token as the server keeps it: its SHA-256, in hex. Push tokens are kept
// with it too, as the sign-in they were shared with.
func Digest(token string) string {
	sum := sha256.Sum256([]byte(token))
	return hex.EncodeToString(sum[:])
}

// Identity is whose the phone's data is: the server, and the email signed in with.
func Identity(server, email string) string {
	return strings.ToLower(strings.TrimRight(server, "/")) + " " + strings.ToLower(strings.TrimSpace(email))
}

// Keeper is what a package that keeps the signed-in account's data does as the account changes.
type Keeper struct {
	// LastTry sends what's waiting to go, as identity, signing out, whose routes remote makes.
	LastTry func(ctx context.Context, identity string, remote func(path string) laranative.Remote)
	// ForgetAll forgets everything kept: the account signed out.
	ForgetAll func(ctx context.Context) error
	// ForgetOthers forgets what's kept for anyone but identity, who's signing in.
	ForgetOthers func(ctx context.Context, identity string) error
}

var (
	mu      sync.Mutex
	keepers []Keeper
)

// Register adds k, from a package's init.
func Register(k Keeper) {
	mu.Lock()
	defer mu.Unlock()
	keepers = append(keepers, k)
}

func each() []Keeper {
	mu.Lock()
	defer mu.Unlock()
	return append([]Keeper{}, keepers...)
}

// LastTry has each keeper send what's waiting, as identity, signing out.
func LastTry(ctx context.Context, identity string, remote func(path string) laranative.Remote) {
	for _, k := range each() {
		k.LastTry(ctx, identity, remote)
	}
}

// ForgetAll has each keeper forget everything it keeps, each tried.
func ForgetAll(ctx context.Context) error {
	var failed []error
	for _, k := range each() {
		failed = append(failed, k.ForgetAll(ctx))
	}
	return errors.Join(failed...)
}

// ForgetOthers has each keeper forget what it keeps for anyone but identity, each tried.
func ForgetOthers(ctx context.Context, identity string) error {
	var failed []error
	for _, k := range each() {
		failed = append(failed, k.ForgetOthers(ctx, identity))
	}
	return errors.Join(failed...)
}
