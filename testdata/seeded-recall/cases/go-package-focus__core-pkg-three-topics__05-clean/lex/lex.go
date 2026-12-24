package lex

import "strings"

func Tokens(s string) []string { return strings.Fields(s) }
func Count(s string) int       { return len(Tokens(s)) }
