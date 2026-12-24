package core

import "time"

func Backoff(attempt int) time.Duration { return time.Duration(1<<attempt) * 100 * time.Millisecond }
