package cal

import (
	"fmt"
	"time"
)

type Year int
type Day int

func NewDate(y Year, m time.Month, d Day) (string, error) {
	if m < 1 || m > 12 || d < 1 || d > 31 {
		return "", fmt.Errorf("invalid date %d-%d-%d", y, m, d)
	}
	return fmt.Sprintf("%04d-%02d-%02d", int(y), int(m), int(d)), nil
}
