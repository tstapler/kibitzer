package bank

type Base struct {
	ID      string
	Owner   string
	Balance int
}

func (b *Base) Deposit(n int)     { b.Balance += n }
func (b *Base) Statement() string { return b.Owner + ":" + b.ID }
