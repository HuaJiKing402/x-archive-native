pluginManagement {
    repositories {
        // 国内镜像在前：这台机器走代理访问 google() 只有 ~180 KB/s，
        // 镜像能到几十 MB/s，首次下载 AGP/Kotlin 差别是十几分钟 vs 一分钟
        maven("https://maven.aliyun.com/repository/gradle-plugin")
        maven("https://maven.aliyun.com/repository/google")
        maven("https://maven.aliyun.com/repository/public")
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        maven("https://maven.aliyun.com/repository/google")
        maven("https://maven.aliyun.com/repository/public")
        google()
        mavenCentral()
    }
}

rootProject.name = "x-archive"
include(":app")
