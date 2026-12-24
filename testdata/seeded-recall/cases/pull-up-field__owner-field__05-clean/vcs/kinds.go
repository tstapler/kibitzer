package vcs

type Repo struct {
	Resource
	Stars int
}

type Gist struct {
	Resource
	Files int
}
