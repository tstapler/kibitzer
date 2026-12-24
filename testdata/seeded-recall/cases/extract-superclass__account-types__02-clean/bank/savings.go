package bank

type Savings struct {
	Base
	Rate float64
}

func (s *Savings) Withdraw(n int) bool {
	if s.Balance < n {
		return false
	}
	s.Balance -= n
	return true
}
