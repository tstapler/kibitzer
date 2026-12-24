package signup

import (
	"errors"
	"fmt"
	"strings"
	"unicode"
)

type Store interface {
	EmailTaken(email string) bool
	Save(u User) error
}

type User struct {
	Email string
	Name  string
	Age   int
	Tags  []string
}

func Register(s Store, email, name string, age int, tags []string) (User, error) {
	email, err := normalizeEmail(email)
	if err != nil {
		return User{}, err
	}
	if s.EmailTaken(email) {
		return User{}, fmt.Errorf("email %s already registered", email)
	}
	name, err = validName(name)
	if err != nil {
		return User{}, err
	}
	if age < 13 || age > 120 {
		return User{}, errors.New("age out of range")
	}
	u := User{Email: email, Name: name, Age: age, Tags: cleanTags(tags)}
	if err := s.Save(u); err != nil {
		return User{}, fmt.Errorf("saving user: %w", err)
	}
	return u, nil
}

func normalizeEmail(e string) (string, error) {
	e = strings.ToLower(strings.TrimSpace(e))
	if !strings.Contains(e, "@") || strings.HasPrefix(e, "@") || strings.HasSuffix(e, "@") {
		return "", errors.New("invalid email")
	}
	return e, nil
}

func validName(n string) (string, error) {
	n = strings.TrimSpace(n)
	if len(n) < 2 {
		return "", errors.New("name too short")
	}
	for _, r := range n {
		if !unicode.IsLetter(r) && r != ' ' && r != '-' && r != '\'' {
			return "", fmt.Errorf("illegal character %q in name", r)
		}
	}
	return n, nil
}

func cleanTags(tags []string) []string {
	seen := map[string]bool{}
	var out []string
	for _, t := range tags {
		t = strings.ToLower(strings.TrimSpace(t))
		if t != "" && !seen[t] {
			seen[t] = true
			out = append(out, t)
		}
	}
	if len(out) > 5 {
		out = out[:5]
	}
	return out
}
