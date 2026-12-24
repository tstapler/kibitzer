package bank

func Open(id string) *Account {
	a := NewAccount(id)
	a.Deposit(10)
	return a
}
