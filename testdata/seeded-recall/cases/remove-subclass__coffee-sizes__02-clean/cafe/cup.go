package cafe

type Cup struct {
	Name   string
	Ounces int
}

func Small() Cup { return Cup{"small", 8} }
func Large() Cup { return Cup{"large", 16} }

func Total(cs ...Cup) int {
	t := 0
	for _, c := range cs {
		t += c.Ounces
	}
	return t
}
