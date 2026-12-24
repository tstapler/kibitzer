package payroll

type Employee struct {
	Terminated bool
	OnLeave    bool
	Contractor bool
	Intern     bool
	Hours      float64
	Salary     int
}

func isBonusIneligible(e Employee) bool {
	return e.Terminated || e.OnLeave || e.Contractor || e.Intern || e.Hours < 800 || e.Salary <= 0
}

// Bonus returns the annual bonus in dollars.
func Bonus(e Employee) int {
	if isBonusIneligible(e) {
		return 0
	}
	return e.Salary / 20
}
