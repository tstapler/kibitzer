package zoo

type Animal struct{ Name string }

func (a *Animal) Eat() string { return a.Name + " eats" }
func (a *Animal) Fly(h int) int {
	if h > 100 {
		return 100
	}
	return h
}
