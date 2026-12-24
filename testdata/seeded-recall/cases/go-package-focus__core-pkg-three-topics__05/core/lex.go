package core

import "strings"

func Tokens(s string) []string { return strings.Fields(s) }
func CountTokens(s string) int { return len(Tokens(s)) }
