package textx

import "strings"

func Slug(s string) string  { return strings.ReplaceAll(strings.ToLower(s), " ", "-") }
func Title(s string) string { return strings.ToUpper(s[:1]) + s[1:] }
