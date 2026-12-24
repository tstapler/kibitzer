package helpers

import (
	"strconv"
	"strings"
)

func CronMinute(expr string) (int, error) {
	f := strings.Fields(expr)
	return strconv.Atoi(f[0])
}
