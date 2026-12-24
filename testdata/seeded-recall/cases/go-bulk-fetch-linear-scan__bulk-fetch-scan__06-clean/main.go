package accounts

import (
	"context"
	"log"
)

type Account struct {
	ID    int
	Email string
}

type Client interface {
	ListAccounts(ctx context.Context) ([]Account, error)
	AccountByEmail(ctx context.Context, email string) (*Account, error)
}

func Resolve(ctx context.Context, c Client, email string) (*Account, error) {
	log.Printf("resolving %s", email)
	return c.AccountByEmail(ctx, email)
}
