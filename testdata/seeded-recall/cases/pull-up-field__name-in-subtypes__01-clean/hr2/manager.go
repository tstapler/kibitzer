package hr2

type Manager struct {
	Staff
	Reports int
}

func (m *Manager) Contact() string { return m.Name + " <" + m.Email + "> " + m.Team }
