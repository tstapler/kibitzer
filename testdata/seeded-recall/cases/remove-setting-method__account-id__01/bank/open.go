package bank

func Open(id string) *Account {
	a := NewAccount()
	a.SetID(id)
	a.Deposit(10)
	return a
}
