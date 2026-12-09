//go:build laranative_suite

package phone

import (
	laravel "go.laravel.com"

	"laranative.com/go/suite"
)

// A build for LaraNative's runtime suite serves its routes (conformance/runtime.md).
func init() {
	suitePackages = append(suitePackages, laravel.Package(suite.Package{}))
}
