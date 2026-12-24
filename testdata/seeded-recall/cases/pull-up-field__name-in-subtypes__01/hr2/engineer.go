package hr2

type Engineer struct {
	Staff
	Name  string
	Email string
	Team  string
	Stack string
}

func (e *Engineer) Contact() string { return e.Name + " <" + e.Email + "> " + e.Team }
