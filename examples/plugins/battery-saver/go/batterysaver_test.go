package batterysaver

import (
	"context"
	"encoding/json"
	"testing"

	laranative "laranative.com/go"
)

// phone is a phone saving its battery.
type phone struct{}

func (phone) Call(_ context.Context, function string, _ json.RawMessage) (json.RawMessage, error) {
	if function != "BatterySaver.Status" {
		return nil, laranative.ErrUnavailable
	}
	return json.RawMessage(`{"on":true}`), nil
}

func TestItSaysWhetherThePhoneIsSavingItsBattery(t *testing.T) {
	laranative.Install(phone{})
	on, err := IsOn(context.Background())
	if err != nil || !on {
		t.Fatalf("IsOn() = %v, %v; want true", on, err)
	}
}
