package listeners

import (
	laravel "go.laravel.com"

	"laranative.com/go/tables"
)

var All = []laravel.Listener{
	laravel.Listen(HandleExample),
	// The synced tables sync as the phone comes back online, and in the background.
	tables.Listener(),
}
