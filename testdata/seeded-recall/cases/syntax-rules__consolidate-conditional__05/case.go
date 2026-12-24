package users

import "errors"

var ErrInvalid = errors.New("invalid profile")

type Profile struct {
	Name  string
	Bio   string
	Links []string
	Score int
}

// Normalize validates and tidies a profile.
func Normalize(p Profile) (Profile, error) {
	if p.Name == "" {
		return Profile{}, ErrInvalid
	}
	if len(p.Name) > 64 {
		return Profile{}, ErrInvalid
	}
	if len(p.Links) > 5 {
		p.Links = p.Links[:5]
	}
	if p.Score < 0 {
		p.Score = 0
	}
	return p, nil
}
