// Dev/prod proxy: browser calls /api/* on the Next server, which forwards to FastAPI.
// Local Next.js auth/RBAC route handlers (/api/auth/*, /api/rbac/*) stay on Next.
const API = process.env.STANDLY_API_URL ?? "http://localhost:8000";

/** @type {import('next').NextConfig} */
const nextConfig = {
  reactStrictMode: true,
  async rewrites() {
    return [
      {
        source: "/api/:path((?!auth/|rbac/).*)",
        destination: `${API}/api/:path*`,
      },
    ];
  },
};

export default nextConfig;
