package lib

import "time"

type Library struct {
	titles, authors, isbns []string
	copies                 map[string]int
	loans                  map[string]string
	due                    map[string]time.Time
	renewals               map[string]int
	fines                  map[string]float64
	finePerDay             float64
	members                []string
	suspended              map[string]bool
	joined                 map[string]time.Time
	maxLoans               int
}

func (l *Library) Add(t, a, i string) {
	l.titles = append(l.titles, t)
	l.authors = append(l.authors, a)
	l.isbns = append(l.isbns, i)
	l.copies[i]++
}
func (l *Library) Find(a string) []string {
	var o []string
	for i, x := range l.authors {
		if x == a {
			o = append(o, l.titles[i])
		}
	}
	return o
}
func (l *Library) Available(i string) bool { return l.copies[i] > 0 }
func (l *Library) Lend(m, i string, t time.Time) bool {
	if l.suspended[m] || !l.Available(i) {
		return false
	}
	l.copies[i]--
	l.loans[i] = m
	l.due[i] = t.AddDate(0, 0, 21)
	return true
}
func (l *Library) Return(i string, t time.Time) {
	l.copies[i]++
	if t.After(l.due[i]) {
		l.fines[l.loans[i]] += t.Sub(l.due[i]).Hours() / 24 * l.finePerDay
	}
	delete(l.loans, i)
}
func (l *Library) Renew(i string) bool {
	if l.renewals[i] >= 2 {
		return false
	}
	l.renewals[i]++
	l.due[i] = l.due[i].AddDate(0, 0, 14)
	return true
}
func (l *Library) Owed(m string) float64                      { return l.fines[m] }
func (l *Library) Pay(m string, a float64)                    { l.fines[m] -= a }
func (l *Library) Join(m string, t time.Time)                 { l.members = append(l.members, m); l.joined[m] = t }
func (l *Library) Suspend(m string)                           { l.suspended[m] = true }
func (l *Library) Reinstate(m string)                         { l.suspended[m] = false }
func (l *Library) Tenure(m string, t time.Time) time.Duration { return t.Sub(l.joined[m]) }
func (l *Library) MemberCount() int                           { return len(l.members) }
func (l *Library) LoanLimit() int                             { return l.maxLoans }
