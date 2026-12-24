package hr2

type Manager struct {
	Staff
	Name    string
	Email   string
	Team    string
	Reports int
}

func (m *Manager) Contact() string { return m.Name + " <" + m.Email + "> " + m.Team }
