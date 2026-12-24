package cafe

type Small struct{ Cup }

func (Small) Ounces() int { return 8 }

type Large struct{ Cup }

func (Large) Ounces() int { return 16 }

func Total(cs ...interface{ Ounces() int }) int {
	t := 0
	for _, c := range cs {
		t += c.Ounces()
	}
	return t
}
