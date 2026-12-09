// The phone build: the application as a library LaraNative's phone app loads (native/build.rs
// builds it). It's the same application as main.go's, with no server: the phone app's shell sends
// it the webview's requests and the phone's events.
package main

import (
	"laranative.com/go/phone"

	"app/bootstrap"
)

func init() { phone.Use(bootstrap.Options) }

func main() {}
