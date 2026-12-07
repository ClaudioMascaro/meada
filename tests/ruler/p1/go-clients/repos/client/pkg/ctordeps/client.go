// Package ctordeps: the caller of the constructor passes a field of a struct of dependencies,
// filled from an environment variable one step further up.
package ctordeps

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

type deps struct {
	baseURL string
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
	path := fmt.Sprintf("/ctordeps/repos/%s/%s/git/blobs", owner, repo)
	return c.do(ctx, http.MethodPost, path)
}

func review(ctx context.Context, d deps) error {
	gh := newClient(d.baseURL, &http.Client{})
	return gh.CreateBlob(ctx, "o", "r")
}

func Run(ctx context.Context) error {
	d := deps{baseURL: os.Getenv("CTORDEPS_API_URL")}
	return review(ctx, d)
}
