package backoff

import "time"

func Delay(attempt int) time.Duration { return time.Duration(1<<attempt) * 100 * time.Millisecond }
