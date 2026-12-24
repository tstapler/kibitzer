package team

import "fmt"

type Member struct {
	Name string
	Role string
}

type Team struct {
	title   string
	members []*Member
}

func (t *Team) AddMember(m *Member) error {
	for _, e := range t.members {
		if e.Name == m.Name {
			return fmt.Errorf("duplicate member %s", m.Name)
		}
	}
	t.members = append(t.members, m)
	return nil
}

func (t *Team) GetMembers() []*Member {
	out := make([]*Member, len(t.members))
	copy(out, t.members)
	return out
}

func (t *Team) Size() int { return len(t.members) }
