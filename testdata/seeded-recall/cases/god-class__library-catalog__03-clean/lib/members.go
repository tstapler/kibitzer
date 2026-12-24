package lib

import "time"

type Members struct {
	members   []string
	suspended map[string]bool
	joined    map[string]time.Time
	maxLoans  int
}

func (m *Members) Join(n string, t time.Time)                 { m.members = append(m.members, n); m.joined[n] = t }
func (m *Members) Suspend(n string)                           { m.suspended[n] = true }
func (m *Members) Reinstate(n string)                         { m.suspended[n] = false }
func (m *Members) Count() int                                 { return len(m.members) }
func (m *Members) LoanLimit() int                             { return m.maxLoans }
func (m *Members) Tenure(n string, t time.Time) time.Duration { return t.Sub(m.joined[n]) }
