package bank

type Account struct {
	id      string
	balance int
}

func NewAccount(id string) *Account { return &Account{id: id} }

func (a *Account) ID() string    { return a.id }
func (a *Account) Deposit(n int) { a.balance += n }
