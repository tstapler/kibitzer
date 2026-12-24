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
	accts, err := c.ListAccounts(ctx)
	if err != nil {
		return nil, err
	}
	log.Printf("resolving %s among %d accounts", email, len(accts))
	for i := range accts {
		if accts[i].Email != email {
			continue
		}
		return &accts[i], nil
	}
	return nil, nil
}
