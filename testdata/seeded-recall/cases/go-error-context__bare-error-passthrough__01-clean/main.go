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
		return nil, fmt.Errorf("load: %w", err)
	}
	b, err := validate(a)
	if err != nil {
		return nil, fmt.Errorf("validate: %w", err)
	}
	c, err := normalize(b)
	if err != nil {
		return nil, fmt.Errorf("normalize: %w", err)
	}
	d, err := compress(c)
	if err != nil {
		return nil, fmt.Errorf("compress: %w", err)
	}
	e, err := sign(d)
	if err != nil {
		return nil, fmt.Errorf("sign: %w", err)
	}
	return e, nil
}
