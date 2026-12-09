package feature_test

import (
	"testing"

	"laranative.com/go/view"

	"app/tests"
)

func TestTheWelcomeScreenIsNative(t *testing.T) {
	client := tests.New(t)

	client.Get("/").AssertOK().
		AssertHeader("Content-Type", view.ContentType).
		AssertSee("Your Laravel app, on your phone")
}
