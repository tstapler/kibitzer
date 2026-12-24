package bank

type Checking struct {
	ID        string
	Owner     string
	Balance   int
	Overdraft int
}

func (c *Checking) Deposit(n int) { c.Balance += n }
func (c *Checking) Withdraw(n int) bool {
	if c.Balance+c.Overdraft < n {
		return false
	}
	c.Balance -= n
	return true
}
func (c *Checking) Statement() string { return c.Owner + ":" + c.ID }
