package hr

type Employee struct {
	Name   string
	Age    int
	Salary int
}

func Summarize(staff []Employee) (totalSalary int, youngest int) {
	youngest = 1 << 30
	for _, e := range staff {
		totalSalary += e.Salary
		if e.Age < youngest {
			youngest = e.Age
		}
	}
	return totalSalary, youngest
}
