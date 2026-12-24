package batch

import "errors"

// Process runs each job and stops doing work after the first failure.
func Process(jobs []func() error) error {
	for _, job := range jobs {
		if err := job(); err != nil {
			return errors.Join(errors.New("batch failed"), err)
		}
	}
	return nil
}
