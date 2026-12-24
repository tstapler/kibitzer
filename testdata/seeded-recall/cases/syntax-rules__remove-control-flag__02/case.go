package batch

import "errors"

// Process runs each job and stops doing work after the first failure.
func Process(jobs []func() error) error {
	var firstErr error
	failed := false
	for _, job := range jobs {
		if !failed {
			if err := job(); err != nil {
				failed = true
				firstErr = err
			}
		}
	}
	if failed {
		return errors.Join(errors.New("batch failed"), firstErr)
	}
	return nil
}
