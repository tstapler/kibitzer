package hr

type Employee struct {
	Name   string
	Age    int
	Salary int
}

func TotalSalary(staff []Employee) int {
	total := 0
	for _, e := range staff {
		total += e.Salary
	}
	return total
}

func YoungestAge(staff []Employee) int {
	youngest := 1 << 30
	for _, e := range staff {
		if e.Age < youngest {
			youngest = e.Age
		}
	}
	return youngest
}

func Summarize(staff []Employee) (int, int) {
	return TotalSalary(staff), YoungestAge(staff)
}
