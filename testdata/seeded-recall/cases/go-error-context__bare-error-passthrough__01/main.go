package pipeline

import "fmt"

type Stage func(in []byte) ([]byte, error)

func Run(stages []Stage, in []byte) ([]byte, error) {
	cur := in
	for i, s := range stages {
		out, err := s(cur)
		if err != nil {
			return nil, fmt.Errorf("stage %d: %w", i, err)
		}
		cur = out
	}
	return cur, nil
}

func Prepare(load, validate, normalize, compress, sign Stage, raw []byte) ([]byte, error) {
	a, err := load(raw)
	if err != nil {
		return nil, err
	}
	b, err := validate(a)
	if err != nil {
		return nil, err
	}
	c, err := normalize(b)
	if err != nil {
		return nil, err
	}
	d, err := compress(c)
	if err != nil {
		return nil, err
	}
	e, err := sign(d)
	if err != nil {
		return nil, err
	}
	return e, nil
}
