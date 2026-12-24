package cron

import (
	"strconv"
	"strings"
)

func Minute(expr string) (int, error) {
	f := strings.Fields(expr)
	return strconv.Atoi(f[0])
}
