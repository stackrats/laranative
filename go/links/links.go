// Package links serves the files that let a website's links open the app: Android's
// `/.well-known/assetlinks.json` and iOS's `/.well-known/apple-app-site-association`. Install the
// package where the website runs, with the app's details in its environment:
//
//	LARANATIVE_ANDROID_PACKAGE=com.example.notes
//	LARANATIVE_ANDROID_CERT_SHA256=AB:CD:...
//	LARANATIVE_IOS_APP_ID=TEAMID.com.example.notes
//	LARANATIVE_IOS_PATHS=/join/*    (the paths that open the iOS apps: every one, unless it says)
//
//	// bootstrap/app.go
//	Packages: []laravel.Package{links.Package()},
package links

import (
	"net/http"
	"strings"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

// Associations are the app's details the files give. A list may have several, separated by
// commas: the upload key's and Play's fingerprints, or more than one app.
type Associations struct {
	AndroidPackage      string
	AndroidFingerprints string
	IOSAppIDs           string
	// IOSPaths are the paths whose links open the iOS apps, such as `/join/*`: every path, unless
	// it says. (Android's are in the app, in its deep-link settings.)
	IOSPaths string
}

// FromEnv reads the associations from the environment.
func FromEnv(env *config.Env) Associations {
	return Associations{
		AndroidPackage:      env.String("LARANATIVE_ANDROID_PACKAGE", ""),
		AndroidFingerprints: env.String("LARANATIVE_ANDROID_CERT_SHA256", ""),
		IOSAppIDs:           env.String("LARANATIVE_IOS_APP_ID", ""),
		IOSPaths:            env.String("LARANATIVE_IOS_PATHS", ""),
	}
}

// AssetLinks is Android's file, unless the package or a fingerprint is missing.
func (a Associations) AssetLinks() (any, bool) {
	pkg := strings.TrimSpace(a.AndroidPackage)
	fingerprints := list(a.AndroidFingerprints)
	if pkg == "" || len(fingerprints) == 0 {
		return nil, false
	}
	for i, fingerprint := range fingerprints {
		fingerprints[i] = strings.ToUpper(fingerprint)
	}
	return []any{map[string]any{
		"relation": []string{"delegate_permission/common.handle_all_urls"},
		"target": map[string]any{
			"namespace":                "android_app",
			"package_name":             pkg,
			"sha256_cert_fingerprints": fingerprints,
		},
	}}, true
}

// AppleAppSiteAssociation is iOS's file, unless there's no app: the paths given open the apps, or
// every path.
func (a Associations) AppleAppSiteAssociation() (any, bool) {
	apps := list(a.IOSAppIDs)
	if len(apps) == 0 {
		return nil, false
	}
	paths := list(a.IOSPaths)
	if len(paths) == 0 {
		paths = []string{"/*"}
	}
	components := []any{}
	for _, path := range paths {
		components = append(components, map[string]any{"/": path})
	}
	return map[string]any{
		"applinks": map[string]any{
			"details": []any{map[string]any{
				"appIDs":     apps,
				"components": components,
			}},
		},
	}, true
}

func list(text string) []string {
	found := []string{}
	for _, item := range strings.Split(text, ",") {
		if item = strings.TrimSpace(item); item != "" {
			found = append(found, item)
		}
	}
	return found
}

// Routes serves the two files, or a 404 for a file it has nothing for.
func Routes(route *routing.Router, associations Associations) {
	route.Get("/.well-known/assetlinks.json", func(*web.Request) *web.Response {
		return respond(associations.AssetLinks())
	})
	route.Get("/.well-known/apple-app-site-association", func(*web.Request) *web.Response {
		return respond(associations.AppleAppSiteAssociation())
	})
}

func respond(file any, ok bool) *web.Response {
	if !ok {
		return web.Abort(http.StatusNotFound)
	}
	return web.JSON(file)
}

// Package serves the files from the environment's associations.
func Package() laravel.Package {
	return linksPackage{}
}

type linksPackage struct{}

func (linksPackage) Register(app *laravel.Registrar) error {
	associations := FromEnv(app.Env())
	app.Bare(func(route *routing.Router, _ *config.Config) {
		Routes(route, associations)
	})
	return nil
}
