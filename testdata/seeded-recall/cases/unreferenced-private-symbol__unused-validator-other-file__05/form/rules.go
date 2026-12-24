package form

import "strings"

func validateName(s string) bool  { return len(s) > 1 }
func validateEmail(s string) bool { return strings.Contains(s, "@") }
func validateZip(s string) bool   { return len(s) == 5 }
