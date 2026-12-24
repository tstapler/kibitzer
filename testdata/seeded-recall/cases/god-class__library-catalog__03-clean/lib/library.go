package lib

import "time"

type Library struct {
	Catalog Catalog
	Loans   Loans
	Members Members
}

func (l *Library) Lend(m, i string, t time.Time) bool {
	if l.Members.suspended[m] || !l.Catalog.Available(i) {
		return false
	}
	l.Catalog.copies[i]--
	return l.Loans.Lend(m, i, t)
}
