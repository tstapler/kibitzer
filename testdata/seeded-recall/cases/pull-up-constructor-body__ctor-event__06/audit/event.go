package audit

import "time"

type Event struct {
	At     time.Time
	Source string
}
