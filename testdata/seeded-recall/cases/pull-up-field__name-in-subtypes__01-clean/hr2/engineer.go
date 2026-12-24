package hr2

type Engineer struct {
	Staff
	Stack string
}

func (e *Engineer) Contact() string { return e.Name + " <" + e.Email + "> " + e.Team }
