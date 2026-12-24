package zoo

type Animal struct{ Name string }

func (a *Animal) Eat() string { return a.Name + " eats" }
