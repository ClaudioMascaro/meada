// Package ctorarg: the base is a parameter of the constructor, and the caller of the constructor
// gives it an environment variable.
package ctorarg

import (
	"context"
	"fmt"
	"net/http"
	"os"
)

type client struct {
	BaseURL string
	HTTP    *http.Client
}

func newClient(baseURL string, httpClient *http.Client) *client {
	return &client{BaseURL: baseURL, HTTP: httpClient}
}

func (c *client) do(ctx context.Context, method, path string) error {
	req, err := http.NewRequestWithContext(ctx, method, c.BaseURL+path, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTP.Do(req)
	return err
}

func (c *client) CreateBlob(ctx context.Context, owner, repo string) error {
	path := fmt.Sprintf("/ctorarg/repos/%s/%s/git/blobs", owner, repo)
	return c.do(ctx, http.MethodPost, path)
}

func Run(ctx context.Context) error {
	gh := newClient(os.Getenv("CTORARG_API_URL"), &http.Client{})
	return gh.CreateBlob(ctx, "o", "r")
}
