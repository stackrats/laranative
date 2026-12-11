// Package purchases sells in-app purchases and subscriptions through the phone's store: Google Play
// Billing on Android, StoreKit on iOS. A purchase's Token is for the app's server to check with the
// store before it gives what was bought; then the app finishes it.
package purchases

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Product is a product, as the store sells it.
type Product struct {
	ID          string `json:"id"`
	Title       string `json:"title"`
	Description string `json:"description"`
	Price       string `json:"price"`
}

// Purchase is a purchase, as the store has it.
type Purchase struct {
	Product string `json:"product"`
	ID      string `json:"id"`
	Token   string `json:"token"`
	State   string `json:"state"`
}

// IsPurchased is whether it's paid for, rather than waiting on the owner.
func (p Purchase) IsPurchased() bool { return p.State == "purchased" }

// Products is the products with these IDs, as the store sells them.
func Products(ctx context.Context, ids ...string) ([]Product, error) {
	answer, err := laranative.Call(ctx, "Purchases.Products", map[string]any{"ids": append([]string{}, ids...)})
	if err != nil {
		return nil, err
	}
	var result struct {
		Products []Product `json:"products"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return nil, &laranative.UnexpectedError{Function: "Purchases.Products", Details: err.Error()}
		}
	}
	return result.Products, nil
}

// Buy buys the product id, with the store's own sheet: false when the owner cancels.
func Buy(ctx context.Context, id string) (Purchase, bool, error) {
	answer, err := laranative.Call(ctx, "Purchases.Buy", map[string]any{"id": id})
	if err != nil {
		return Purchase{}, false, err
	}
	var result struct {
		Purchase *Purchase `json:"purchase"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return Purchase{}, false, &laranative.UnexpectedError{Function: "Purchases.Buy", Details: err.Error()}
		}
	}
	if result.Purchase == nil {
		return Purchase{}, false, nil
	}
	return *result.Purchase, true, nil
}

// Owned is what the owner has, as the store has it, for restoring purchases.
func Owned(ctx context.Context) ([]Purchase, error) {
	answer, err := laranative.Call(ctx, "Purchases.Owned", map[string]any{})
	if err != nil {
		return nil, err
	}
	var result struct {
		Purchases []Purchase `json:"purchases"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return nil, &laranative.UnexpectedError{Function: "Purchases.Owned", Details: err.Error()}
		}
	}
	return result.Purchases, nil
}

// Finish tells the store the app has given what was bought: consumable, for something bought again
// and again, which it uses up.
func Finish(ctx context.Context, purchase Purchase, consumable bool) error {
	_, err := laranative.Call(ctx, "Purchases.Finish", map[string]any{"id": purchase.ID, "token": purchase.Token, "consumable": consumable})
	return err
}
