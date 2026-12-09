// The phone build: the application as a library LaraNative's phone app loads.
package main

import (
	"laranative.com/go/phone"

	"app/bootstrap"
)

func init() { phone.Use(bootstrap.Options) }

func main() {}
