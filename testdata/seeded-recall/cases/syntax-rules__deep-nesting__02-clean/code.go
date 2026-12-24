package tokens

import "strings"

type Token struct {
	Kind string
	Text string
}

func isDigit(c byte) bool { return c >= '0' && c <= '9' }

func scanNumber(src string, i int) int {
	j := i
	for j < len(src) {
		switch {
		case isDigit(src[j]):
			j++
		case src[j] == '.' && j+1 < len(src) && isDigit(src[j+1]):
			j += 2
		default:
			return j
		}
	}
	return j
}

func Lex(src string) []Token {
	var out []Token
	i := 0
	for i < len(src) {
		c := src[i]
		switch {
		case c == ' ':
			i++
		case isDigit(c):
			j := scanNumber(src, i)
			out = append(out, Token{"num", src[i:j]})
			i = j
		default:
			if strings.ContainsRune("+-*/()", rune(c)) {
				out = append(out, Token{"op", string(c)})
			}
			i++
		}
	}
	return out
}
