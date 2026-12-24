package bank

type Savings struct {
	ID      string
	Owner   string
	Balance int
	Rate    float64
}

func (s *Savings) Deposit(n int) { s.Balance += n }
func (s *Savings) Withdraw(n int) bool {
	if s.Balance < n {
		return false
	}
	s.Balance -= n
	return true
}
func (s *Savings) Statement() string { return s.Owner + ":" + s.ID }
