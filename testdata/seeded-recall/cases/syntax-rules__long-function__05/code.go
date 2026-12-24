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
	email = strings.ToLower(strings.TrimSpace(email))
	if !strings.Contains(email, "@") || strings.HasPrefix(email, "@") || strings.HasSuffix(email, "@") {
		return User{}, errors.New("invalid email")
	}
	if s.EmailTaken(email) {
		return User{}, fmt.Errorf("email %s already registered", email)
	}
	name = strings.TrimSpace(name)
	if len(name) < 2 {
		return User{}, errors.New("name too short")
	}
	for _, r := range name {
		if !unicode.IsLetter(r) && r != ' ' && r != '-' && r != '\'' {
			return User{}, fmt.Errorf("illegal character %q in name", r)
		}
	}
	if age < 13 || age > 120 {
		return User{}, errors.New("age out of range")
	}
	seen := map[string]bool{}
	var clean []string
	for _, t := range tags {
		t = strings.ToLower(strings.TrimSpace(t))
		if t == "" || seen[t] {
			continue
		}
		seen[t] = true
		clean = append(clean, t)
	}
	if len(clean) > 5 {
		clean = clean[:5]
	}
	u := User{Email: email, Name: name, Age: age, Tags: clean}
	if err := s.Save(u); err != nil {
		return User{}, fmt.Errorf("saving user: %w", err)
	}
	return u, nil
}
