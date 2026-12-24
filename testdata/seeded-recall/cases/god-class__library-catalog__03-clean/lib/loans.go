package lib

import "time"

type Loans struct {
	loans      map[string]string
	due        map[string]time.Time
	renewals   map[string]int
	fines      map[string]float64
	finePerDay float64
}

func (l *Loans) Lend(m, i string, t time.Time) bool {
	l.loans[i] = m
	l.due[i] = t.AddDate(0, 0, 21)
	return true
}

func (l *Loans) Return(i string, t time.Time) {
	if t.After(l.due[i]) {
		l.fines[l.loans[i]] += t.Sub(l.due[i]).Hours() / 24 * l.finePerDay
	}
	delete(l.loans, i)
}

func (l *Loans) Renew(i string) bool {
	if l.renewals[i] >= 2 {
		return false
	}
	l.renewals[i]++
	l.due[i] = l.due[i].AddDate(0, 0, 14)
	return true
}

func (l *Loans) Owed(m string) float64   { return l.fines[m] }
func (l *Loans) Pay(m string, a float64) { l.fines[m] -= a }
