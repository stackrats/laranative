// Package calendar adds an event to the phone's calendar, with the calendar's own screen: the owner
// checks it, picks the calendar, and adds it, so the app asks for no permission. iOS says whether
// they saved it; Android's calendars don't, so there the app learns only that the screen opened.
package calendar

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"time"

	laranative "laranative.com/go"
)

// Outcome is what became of an event [Event.Add] showed.
type Outcome string

const (
	// Saved: the owner saved it to their calendar (iOS).
	Saved Outcome = "saved"
	// Cancelled: the owner closed the calendar's screen without saving it (iOS).
	Cancelled Outcome = "cancelled"
	// Opened: the calendar's screen opened, filled in. Android's calendars don't say whether the
	// owner saved it.
	Opened Outcome = "opened"
)

// Event is an event to add, which [NewEvent] makes.
type Event struct {
	title           string
	starts, ends    *time.Time
	allDay          bool
	location, notes *string
}

// NewEvent is an event titled title, to [Event.Add].
func NewEvent(title string) Event { return Event{title: title} }

// Starts is when it starts.
func (e Event) Starts(at time.Time) Event { e.starts = &at; return e }

// Ends is when it ends: an hour after it starts, unless it says.
func (e Event) Ends(at time.Time) Event { e.ends = &at; return e }

// AllDay makes it all day, on the day it starts.
func (e Event) AllDay() Event { e.allDay = true; return e }

// Location is where it is.
func (e Event) Location(location string) Event { e.location = &location; return e }

// Notes are notes on it.
func (e Event) Notes(notes string) Event { e.notes = &notes; return e }

// Add shows the calendar's screen for it, filled in, for the owner to add. On iOS it waits for
// them: [Saved] or [Cancelled]. Android's calendars don't say, so there it's [Opened] once the
// screen shows. An answer with no outcome is a [laranative.UnexpectedError].
func (e Event) Add(ctx context.Context) (Outcome, error) {
	starts := time.Now()
	if e.starts != nil {
		starts = *e.starts
	}
	ends := starts.Add(time.Hour)
	if e.ends != nil {
		ends = *e.ends
	}
	answer, err := laranative.Call(ctx, "Calendar.Add", map[string]any{
		"title":    e.title,
		"starts":   starts.UnixMilli(),
		"ends":     ends.UnixMilli(),
		"all_day":  e.allDay,
		"location": e.location,
		"notes":    e.notes,
	})
	if err != nil {
		return "", err
	}
	var result struct {
		Outcome Outcome `json:"outcome"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return "", &laranative.UnexpectedError{Function: "Calendar.Add", Details: err.Error()}
		}
	}
	switch result.Outcome {
	case Saved, Cancelled, Opened:
		return result.Outcome, nil
	}
	return "", &laranative.UnexpectedError{
		Function: "Calendar.Add",
		Details:  fmt.Sprintf("it has no outcome, saved, cancelled or opened: %s", answer),
	}
}
