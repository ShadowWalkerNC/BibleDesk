import type { NextConfig } from "next";

const devOrigins = ['localhost', '127.0.0.1'];
if (process.env.BASE44_PUBLIC_HOST_SUFFIX) {
  devOrigins.push(`3000-${process.env.BASE44_PUBLIC_HOST_SUFFIX}`);
}

const nextConfig: NextConfig = {
  output: "standalone",
  devIndicators: false,
  serverExternalPackages: ['@electric-sql/pglite'],
  // Allow localhost, 127.0.0.1, and optional Base44 preview origin to access dev assets/HMR.
  allowedDevOrigins: devOrigins,
};

export default nextConfig;
