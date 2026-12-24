package payroll

type Employee struct {
	Terminated bool
	OnLeave    bool
	Contractor bool
	Intern     bool
	Hours      float64
	Salary     int
}

// Bonus returns the annual bonus in dollars.
func Bonus(e Employee) int {
	if e.Terminated {
		return 0
	}
	if e.OnLeave {
		return 0
	}
	if e.Contractor {
		return 0
	}
	if e.Intern {
		return 0
	}
	if e.Hours < 800 {
		return 0
	}
	if e.Salary <= 0 {
		return 0
	}
	return e.Salary / 20
}
