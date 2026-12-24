package svc

import (
	"strings"

	"m/cache"
)

func Upper(c *cache.Cache, id int) string {
	v, _ := c.Get(id)
	return strings.ToUpper(v)
}
