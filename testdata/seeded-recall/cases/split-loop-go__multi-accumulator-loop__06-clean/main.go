package textstat

import "unicode"

func Words(s string) int {
	words := 0
	inWord := false
	for _, r := range s {
		if unicode.IsSpace(r) {
			inWord = false
		} else if !inWord {
			inWord = true
			words++
		}
	}
	return words
}

func Vowels(s string) int {
	vowels := 0
	for _, r := range s {
		switch unicode.ToLower(r) {
		case 'a', 'e', 'i', 'o', 'u':
			vowels++
		}
	}
	return vowels
}

func Count(s string) (words, vowels int) {
	return Words(s), Vowels(s)
}
