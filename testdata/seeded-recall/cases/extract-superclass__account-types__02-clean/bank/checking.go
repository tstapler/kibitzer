package bank

type Checking struct {
	Base
	Overdraft int
}

func (c *Checking) Withdraw(n int) bool {
	if c.Balance+c.Overdraft < n {
		return false
	}
	c.Balance -= n
	return true
}
