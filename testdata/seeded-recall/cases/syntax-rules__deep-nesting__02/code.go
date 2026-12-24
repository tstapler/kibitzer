package tokens

import "strings"

type Token struct {
	Kind string
	Text string
}

func Lex(src string) []Token {
	var out []Token
	i := 0
	for i < len(src) {
		c := src[i]
		if c != ' ' {
			if c >= '0' && c <= '9' {
				j := i
				for j < len(src) {
					if src[j] >= '0' && src[j] <= '9' {
						j++
					} else {
						if src[j] == '.' {
							if j+1 < len(src) {
								if src[j+1] >= '0' && src[j+1] <= '9' {
									j += 2
									continue
								}
							}
						}
						break
					}
				}
				out = append(out, Token{"num", src[i:j]})
				i = j
				continue
			}
			if strings.ContainsRune("+-*/()", rune(c)) {
				out = append(out, Token{"op", string(c)})
			}
		}
		i++
	}
	return out
}
