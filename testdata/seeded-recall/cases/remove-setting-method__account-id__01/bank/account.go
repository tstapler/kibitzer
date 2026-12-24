package bank

type Account struct {
	id      string
	balance int
}

func NewAccount() *Account { return &Account{} }

func (a *Account) SetID(id string) { a.id = id }
func (a *Account) ID() string      { return a.id }
func (a *Account) Deposit(n int)   { a.balance += n }
